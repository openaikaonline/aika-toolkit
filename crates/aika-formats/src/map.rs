//! Clean-room parsers for Aika Online terrain and world map formats (`Env/*`):
//! - `.hgt` (sector `256x256` signed `i16` heightmap, or `4096x4096` world heightmap)
//! - `.att` (sector `256x256` `u16` cell attribute bitmask)
//! - `.clr` (sector `256x256` `u16` RGB565 ground lightmap/color)
//! - `.akm` (`197,208`-byte sector map: 6 B header, `128x128` 10-byte tile cells,
//!   `129x129` `i16` vertex heights, lighting tail)
//! - `z*.dat` (sector object placement list: 2 B `(sx, sy)` + `N * 40` B records)
//! - `NaviMeshData.nvi` (global navigation mesh, `magic = 7777`)

use thiserror::Error;

/// Sector heightmap/attribute/color grid dimension (`256 x 256` cells).
pub const SECTOR_GRID_DIM: usize = 256;
/// Exact byte size of a sector `.hgt`, `.att`, or `.clr` file (`256 * 256 * 2`).
pub const SECTOR_U16_GRID_BYTES: usize = SECTOR_GRID_DIM * SECTOR_GRID_DIM * 2;
/// World heightmap dimension (`4096 x 4096` = `16 x 16` sectors).
pub const WORLD_HGT_DIM: usize = 4096;
/// Exact byte size of the world heightmap (`4 + 4096 * 4096 * 2`).
pub const WORLD_HGT_BYTES: usize = 4 + WORLD_HGT_DIM * WORLD_HGT_DIM * 2;

/// `.akm` tile grid dimension (`128 x 128` tile cells, `2.0` world units per tile).
pub const AKM_TILE_DIM: usize = 128;
/// `.akm` vertex height grid dimension (`129 x 129`, sharing borders between adjacent sectors).
pub const AKM_HEIGHT_DIM: usize = 129;
/// Exact byte size of an `.akm` sector file with a 3-byte zone tag.
pub const AKM_FILE_BYTES: usize = 197_208;
/// Only zone-tag length supported by the fixed 6-byte `.akm` header (`"z01"`).
pub const AKM_ZONE_TAG_LEN: u8 = 3;

/// Number of terrain material indices in the triangular tile ID table (`0..40`).
pub const AKM_TILE_MATERIALS: usize = 40;
/// Variants per `(material_a, material_b)` pair (`0..5`).
pub const AKM_TILE_VARIANTS: usize = 5;
/// Void/untextured sentinel tile IDs (`(39, 39, 0)` and `(39, 39, 1)`).
pub const AKM_VOID_TILE_BASE: u16 = 4095;

/// Confirmed vertical height scale (`0.1` world units per `i16` height unit).
pub const HEIGHT_SCALE: f32 = 0.1;
/// Confirmed sector width/depth in world units (`256.0 x 256.0`).
pub const SECTOR_WORLD_SIZE: f32 = 256.0;

/// Byte size of one object placement record in `z*.dat`.
pub const ZDAT_RECORD_BYTES: usize = 40;
/// Expected magic number of `NaviMeshData.nvi`.
pub const NVI_MAGIC: u32 = 7777;

/// Errors encountered while parsing map data.
#[derive(Debug, Error)]
pub enum MapError {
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
    /// Error message: `invalid file size for {kind}: expected {expected} bytes, got {actual}`.
    #[error("invalid file size for {kind}: expected {expected} bytes, got {actual}")]
    InvalidSize {
        /// Kind of map file being parsed.
        kind: &'static str,
        /// Expected value.
        expected: usize,
        /// Actual value encountered.
        actual: usize,
    },
    /// Error message: `unsupported .akm zone-tag length {found} at offset 0x0 (expected {expected})`.
    #[error("unsupported .akm zone-tag length {found} at offset 0x0 (expected {expected})")]
    UnsupportedAkmZoneTagLen {
        /// Expected value.
        expected: u8,
        /// Value encountered in the input.
        found: u8,
    },
    /// Error message: `invalid z*.dat size {actual}: must be 2 + N * 40 bytes`.
    #[error("invalid z*.dat size {actual}: must be 2 + N * 40 bytes")]
    InvalidZDatSize {
        /// Actual value encountered.
        actual: usize,
    },
    /// Error message: `non-finite float in {kind} at offset 0x{offset:X}`.
    #[error("non-finite float in {kind} at offset 0x{offset:X}")]
    NonFiniteFloat {
        /// Kind of map file being parsed.
        kind: &'static str,
        /// Byte offset associated with the error.
        offset: usize,
    },
    /// Error message: `invalid .nvi magic 0x{found:08X} at offset 0x0 (expected {expected})`.
    #[error("invalid .nvi magic 0x{found:08X} at offset 0x0 (expected {expected})")]
    InvalidNviMagic {
        /// Expected value.
        expected: u32,
        /// Value encountered in the input.
        found: u32,
    },
    /// Error message: `out-of-range .nvi triangle index {index} >= vertex_count {vertex_count} at offset 0x{offset:X}`.
    #[error(
        "out-of-range .nvi triangle index {index} >= vertex_count {vertex_count} at offset 0x{offset:X}"
    )]
    InvalidNviIndex {
        /// Byte offset associated with the error.
        offset: usize,
        /// Index that failed validation.
        index: u16,
        /// Number of vertices available in the cell.
        vertex_count: usize,
    },
    /// Error message: `trailing {remaining} unconsumed bytes at offset 0x{offset:X} in {kind}`.
    #[error("trailing {remaining} unconsumed bytes at offset 0x{offset:X} in {kind}")]
    TrailingBytes {
        /// Kind of map file being parsed.
        kind: &'static str,
        /// Byte offset associated with the error.
        offset: usize,
        /// Number of unconsumed bytes.
        remaining: usize,
    },
}

/// A byte cursor used while parsing a binary file.
struct Cursor<'a> {
    /// Source bytes read by the cursor.
    data: &'a [u8],
    /// Current byte offset.
    pos: usize,
}

impl<'a> Cursor<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    fn take(&mut self, n: usize) -> Result<&'a [u8], MapError> {
        let end = self.pos.checked_add(n).ok_or(MapError::UnexpectedEof {
            offset: self.pos,
            need: n,
            len: self.data.len(),
        })?;
        if end > self.data.len() {
            return Err(MapError::UnexpectedEof {
                offset: self.pos,
                need: n,
                len: self.data.len(),
            });
        }
        let s = &self.data[self.pos..end];
        self.pos = end;
        Ok(s)
    }

    fn read_u8(&mut self) -> Result<u8, MapError> {
        Ok(self.take(1)?[0])
    }

    fn read_u16(&mut self) -> Result<u16, MapError> {
        let b = self.take(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }

    fn read_i16(&mut self) -> Result<i16, MapError> {
        let b = self.take(2)?;
        Ok(i16::from_le_bytes([b[0], b[1]]))
    }

    fn read_u32(&mut self) -> Result<u32, MapError> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn read_f32(&mut self, kind: &'static str) -> Result<f32, MapError> {
        let off = self.pos;
        let b = self.take(4)?;
        let v = f32::from_le_bytes([b[0], b[1], b[2], b[3]]);
        if !v.is_finite() {
            return Err(MapError::NonFiniteFloat { kind, offset: off });
        }
        Ok(v)
    }
}

// ---------------------------------------------------------------------------
// .hgt — Heightmap (256x256 i16 sector or 4096x4096 i16 world)
// ---------------------------------------------------------------------------

/// Parsed terrain height file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HgtFile {
    /// Height grid width in samples.
    pub width: usize,
    /// Height grid height in samples.
    pub height: usize,
    /// Version stored in the height file header.
    pub header_version: Option<u32>,
    /// Row-major (`row = Z`, `col = X`) signed 16-bit heights (`world_y = raw * 0.1`).
    pub heights: Vec<i16>,
}

impl HgtFile {
    /// Returns the world-space height at integer `(x, z)` clamped to grid bounds.
    pub fn sample_world_y(&self, x: usize, z: usize) -> f32 {
        let cx = x.min(self.width.saturating_sub(1));
        let cz = z.min(self.height.saturating_sub(1));
        self.heights[cz * self.width + cx] as f32 * HEIGHT_SCALE
    }

    /// Bilinearly samples the world-space height at sector-local `(x, z)`.
    pub fn sample_bilinear_y(&self, x: f32, z: f32) -> f32 {
        let max_x = (self.width.saturating_sub(1)) as f32;
        let max_z = (self.height.saturating_sub(1)) as f32;
        let fx = x.clamp(0.0, max_x);
        let fz = z.clamp(0.0, max_z);
        let x0 = (fx.floor() as usize).min(self.width.saturating_sub(2));
        let z0 = (fz.floor() as usize).min(self.height.saturating_sub(2));
        let tx = fx - x0 as f32;
        let tz = fz - z0 as f32;
        let h00 = self.heights[z0 * self.width + x0] as f32;
        let h10 = self.heights[z0 * self.width + x0 + 1] as f32;
        let h01 = self.heights[(z0 + 1) * self.width + x0] as f32;
        let h11 = self.heights[(z0 + 1) * self.width + x0 + 1] as f32;
        let top = h00 * (1.0 - tx) + h10 * tx;
        let bot = h01 * (1.0 - tx) + h11 * tx;
        (top * (1.0 - tz) + bot * tz) * HEIGHT_SCALE
    }
}

pub fn parse_hgt(data: &[u8]) -> Result<HgtFile, MapError> {
    let (width, height, header_version, start) = if data.len() == SECTOR_U16_GRID_BYTES {
        (SECTOR_GRID_DIM, SECTOR_GRID_DIM, None, 0usize)
    } else if data.len() == WORLD_HGT_BYTES {
        let ver = u32::from_le_bytes([data[0], data[1], data[2], data[3]]);
        (WORLD_HGT_DIM, WORLD_HGT_DIM, Some(ver), 4usize)
    } else {
        return Err(MapError::InvalidSize {
            kind: ".hgt",
            expected: SECTOR_U16_GRID_BYTES,
            actual: data.len(),
        });
    };

    let count = width * height;
    let mut heights = Vec::with_capacity(count);
    for chunk in data[start..].as_chunks::<2>().0 {
        heights.push(i16::from_le_bytes(*chunk));
    }
    Ok(HgtFile {
        width,
        height,
        header_version,
        heights,
    })
}

// ---------------------------------------------------------------------------
// .att — Cell Attributes (256x256 u16 bitmask)
// ---------------------------------------------------------------------------

/// Observed `.att` cell attribute bit flags (16-bit mask per 1x1 m terrain cell).
///
/// On disk, bits `9`, `13`, `14`, and `15` are never set (`0` cells across both
/// official clients); bit `9` is toggled in memory at runtime as a dynamic blocker.
pub mod att_flags {
    /// Bit 0 (`0x0001`): Impassable / blocked cell (`bit 0 == 0` is walkable) `[CONFIRMED]`.
    /// Proven by `0/505` NPCs (`0.0%`), `19/9,915` mob spawns (`0.2%`), and `69.9%` NavMesh
    /// triangle centroids lying on `bit 0 == 0`.
    pub const BLOCKED: u16 = 0x0001;
    /// Bit 1 (`0x0002`): Client-checked restriction flag. `(flags & 6) != 0` blocks duels, and
    /// attack/target validation rejects cells with bit 1 or 2. The "no-PvP / castle" label is provisional.
    pub const NO_PVP_OR_CASTLE: u16 = 0x0002;
    /// Bit 2 (`0x0004`): Major town safe zone (`163/505` NPCs = `32.3%`, covers all 4 main towns) `[CONFIRMED]`.
    pub const TOWN_SAFE_ZONE: u16 = 0x0004;
    /// Bit 3 (`0x0008`): Client-checked flag that skips effect/object spawning in the mesh-array
    /// loader (`if (flags & 8) return`). The "battle subzone" label is provisional.
    pub const BATTLE_SUBZONE: u16 = 0x0008;
    /// Bit 4 (`0x0010`): Sheltered / indoor zone; the weather renderer skips rain/snow when set `[CONFIRMED]`.
    pub const DUNGEON_OR_INDOOR: u16 = 0x0010;
    /// Bit 5 (`0x0020`): No client read located; the "region flag A" label is data-derived `[HYPOTHESIS]`.
    pub const REGION_FLAG_A: u16 = 0x0020;
    /// Bit 6 (`0x0040`): Secondary movement/pathfinding block, tested together with bit 0
    /// (`(att & 0x41) == 0`) `[CONFIRMED]`.
    pub const SECONDARY_BLOCKED: u16 = 0x0040;
    /// Bit 7 (`0x0080`): Special terrain zone tested as an exact mask (`att == 0x80`) `[CONFIRMED]`.
    pub const SPECIAL_TERRAIN_ZONE: u16 = 0x0080;
    /// Bit 8 (`0x0100`): Client-checked zone that blocks teleportation; the "region flag B" label is provisional.
    pub const REGION_FLAG_B: u16 = 0x0100;
    /// Bit 9 (`0x0200`): Runtime-only dynamic occupancy/gate blocker. It is
    /// always `0` on disk; the client toggles it in memory and pathfinding
    /// treats it like bit 0/6.
    pub const DYNAMIC_BLOCKED: u16 = 0x0200;
    /// Bit 10 (`0x0400`): No client read located; the "submerged basin" label is data-derived `[HYPOTHESIS]`.
    pub const SUBMERGED_BASIN: u16 = 0x0400;
    /// Bit 11 (`0x0800`): No client read located; the "special war pad" label is data-derived `[HYPOTHESIS]`.
    pub const SPECIAL_WAR_PAD: u16 = 0x0800;
    /// Bit 12 (`0x1000`): Fishing allowed. The client rejects fishing when this bit is clear `[CONFIRMED]`.
    pub const FISHING_ALLOWED: u16 = 0x1000;

    /// Returns `true` when the cell is walkable: bits 0, 6 and the runtime-only
    /// bit 9 must all be clear.
    #[must_use]
    pub const fn is_walkable(mask: u16) -> bool {
        (mask & (BLOCKED | SECONDARY_BLOCKED | DYNAMIC_BLOCKED)) == 0
    }

    /// Returns a stable `snake_case` name for a single `.att` bit index (`0..=15`).
    #[must_use]
    pub const fn bit_name(bit: u8) -> &'static str {
        match bit {
            0 => "blocked",
            1 => "no_pvp_or_castle",
            2 => "town_safe_zone",
            3 => "battle_subzone",
            4 => "dungeon_or_indoor",
            5 => "region_flag_a",
            6 => "secondary_blocked",
            7 => "special_terrain_zone",
            8 => "region_flag_b",
            9 => "dynamic_blocked",
            10 => "submerged_basin",
            11 => "special_war_pad",
            12 => "fishing_allowed",
            _ => "unused",
        }
    }

    /// Returns all active flag names set in `mask` in ascending bit order.
    #[must_use]
    pub fn flag_names(mask: u16) -> Vec<&'static str> {
        let mut out = Vec::new();
        for bit in 0..16u8 {
            if (mask & (1u16 << bit)) != 0 {
                out.push(bit_name(bit));
            }
        }
        out
    }
}

/// Parsed terrain attribute file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttFile {
    /// Attribute grid width in cells.
    pub width: usize,
    /// Attribute grid height in cells.
    pub height: usize,
    /// Row-major (`row = Z`, `col = X`) 16-bit attribute masks.
    pub cells: Vec<u16>,
}

pub fn parse_att(data: &[u8]) -> Result<AttFile, MapError> {
    if data.len() != SECTOR_U16_GRID_BYTES {
        return Err(MapError::InvalidSize {
            kind: ".att",
            expected: SECTOR_U16_GRID_BYTES,
            actual: data.len(),
        });
    }
    let mut cells = Vec::with_capacity(SECTOR_GRID_DIM * SECTOR_GRID_DIM);
    for chunk in data.as_chunks::<2>().0 {
        cells.push(u16::from_le_bytes(*chunk));
    }
    Ok(AttFile {
        width: SECTOR_GRID_DIM,
        height: SECTOR_GRID_DIM,
        cells,
    })
}

// ---------------------------------------------------------------------------
// .clr — Vertex/Ground Color Lightmap (256x256 u16 RGB565)
// ---------------------------------------------------------------------------

/// Parsed terrain color file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClrFile {
    /// Color grid width in samples.
    pub width: usize,
    /// Color grid height in samples.
    pub height: usize,
    /// Row-major (`row = Z`, `col = X`) raw RGB565 values (`0x8430` ≈ neutral 50% grey for `MODULATE2X`).
    pub rgb565: Vec<u16>,
}

/// Decodes a 16-bit RGB565 pixel to 8-bit `[R, G, B]`.
pub fn decode_rgb565(v: u16) -> [u8; 3] {
    let r5 = ((v >> 11) & 0x1F) as u8;
    let g6 = ((v >> 5) & 0x3F) as u8;
    let b5 = (v & 0x1F) as u8;
    [
        (r5 << 3) | (r5 >> 2),
        (g6 << 2) | (g6 >> 4),
        (b5 << 3) | (b5 >> 2),
    ]
}

pub fn parse_clr(data: &[u8]) -> Result<ClrFile, MapError> {
    if data.len() != SECTOR_U16_GRID_BYTES {
        return Err(MapError::InvalidSize {
            kind: ".clr",
            expected: SECTOR_U16_GRID_BYTES,
            actual: data.len(),
        });
    }
    let mut rgb565 = Vec::with_capacity(SECTOR_GRID_DIM * SECTOR_GRID_DIM);
    for chunk in data.as_chunks::<2>().0 {
        rgb565.push(u16::from_le_bytes(*chunk));
    }
    Ok(ClrFile {
        width: SECTOR_GRID_DIM,
        height: SECTOR_GRID_DIM,
        rgb565,
    })
}

// ---------------------------------------------------------------------------
// .akm — Aika Map Sector (197,208 B exact)
// ---------------------------------------------------------------------------

/// One 10-byte tile cell in the `128 x 128` `.akm` tile grid (`2.0` world units per cell).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AkmTileCell {
    /// Base tile ID (triangular-40 index into `tileAABB_V.jit` / `MTileAABB_V.jit`).
    pub layer0_tile_id: u16,
    /// Base tile rotation/flip code (`0..7`).
    pub layer0_rot: u8,
    /// Uninitialized C++ struct padding / editor scratch byte `[CONFIRMED]`.
    pub pad_0x03: u8,
    /// Secondary overlay tile ID (`0` when unused; blended via the `JT33`/`JT35` texture alpha channel).
    pub layer1_tile_id: u16,
    /// Secondary tile rotation/flip code (`0..7`).
    pub layer1_rot: u8,
    /// Layer-1 TTile texture ID (`0..39`, clamped by the client); the
    /// historical name `pad_0x07` is misleading. Often holds `0xCD` debug fill
    /// because the client clamps values above 39 to texture 0.
    pub pad_0x07: u8,
    /// Layer-1 TTile atlas UV sub-rect index (`0..97`, clamped by the client);
    /// the historical name `pad_0x08` is misleading.
    pub pad_0x08: u8,
    /// Uninitialized padding byte (`0` in `94.1%` of `layer1 != 0` cells; same distribution on void tiles) `[CONFIRMED]`.
    pub pad_0x09: u8,
}

/// Decoded 80-byte environment/lighting footer at `.akm` offset `0x30208..0x30258`.
#[derive(Debug, Clone, PartialEq)]
pub struct AkmEnvironmentFooter {
    /// `D3DCOLOR` fog color (`[u8; 4]` at `+0x00`) `[CONFIRMED]`; the client feeds it to
    /// `D3DRS_FOGCOLOR` and blends it by the fog alpha.
    pub fog_color: [u8; 4],
    /// Sky texture ID (`u16` at `+0x04`; the client fetches a sky texture when
    /// `< 0x800`; `10000` disables it). Previously named `env_id`.
    pub sky_texture_id: u16,
    /// Weather kind (`u8` at `+0x06`; observed `0, 1, 2, 3, 128`) `[CONFIRMED]`.
    pub weather_kind: u8,
    /// Unused byte (`+0x07`) `[UNKNOWN]`; the client never reads it.
    pub unused_0x07: u8,
    /// Fog start distance in world units (`f32` at `+0x08`; observed `-50..200`) `[CONFIRMED]`.
    pub fog_start: f32,
    /// Fog end distance in world units (`f32` at `+0x0C`; observed `80..400`) `[CONFIRMED]`.
    pub fog_end: f32,
    /// Diffuse light color (`[u8; 4]` at `+0x10`) `[CONFIRMED]` as a light color; "sun" is conventional.
    pub sun_diffuse: [u8; 4],
    /// Ambient light color (`[u8; 4]` at `+0x14`) `[CONFIRMED]` as a light color; "sun" is conventional.
    pub sun_ambient: [u8; 4],
    /// Ambient RGB float scale (`[f32; 3]` at `+0x18..+0x24`; observed `0.0..0.5`) `[CONFIRMED]`.
    pub ambient_rgb_scale: [f32; 3],
    /// Seven unclassified 4-byte groups (`+0x24..+0x40`, default `[128, 128, 128, 0]` / `[255; 4]`) `[UNKNOWN]`.
    pub extra_colors: [[u8; 4]; 7],
    /// Four trailing floats at `+0x40..+0x50` (`0x30248`) `[UNKNOWN]`; semantics not determined.
    pub tail_floats: [f32; 4],
}

/// Parsed AKM terrain sector.
#[derive(Debug, Clone, PartialEq)]
pub struct AkmFile {
    /// Length prefix of `zone_tag` (`+0x00`); always `3` for the fixed header layout.
    pub zone_tag_len: u8,
    /// Three-byte zone tag from the header.
    pub zone_tag: [u8; 3],
    /// Sector X coordinate.
    pub sector_x: u8,
    /// Sector Y coordinate.
    pub sector_y: u8,
    /// `128 x 128` tile cells (`row = Z/2`, `col = X/2`).
    pub tiles: Vec<AkmTileCell>,
    /// `129 x 129` signed `i16` vertex heights (`row = Z/2`, `col = X/2`, `world_y = raw * 0.1`).
    /// Adjacent sectors share exact border rows/columns (`col 128 == next col 0`).
    pub vertex_heights: Vec<i16>,
    /// 16 × 4-byte lighting/ambient groups at offset `0x30208` (`64` B).
    pub light_params: [[u8; 4]; 16],
    /// 4 trailing `f32` sector parameters at offset `0x30258` (`16` B).
    pub tail_floats: [f32; 4],
}

impl AkmFile {
    /// Bilinearly samples the `129 x 129` vertex height grid at sector-local `(x, z)` in `[0, 256]`.
    pub fn sample_bilinear_y(&self, x: f32, z: f32) -> f32 {
        let fx = (x * 0.5).clamp(0.0, 128.0);
        let fz = (z * 0.5).clamp(0.0, 128.0);
        let x0 = (fx.floor() as usize).min(127);
        let z0 = (fz.floor() as usize).min(127);
        let tx = fx - x0 as f32;
        let tz = fz - z0 as f32;
        let h00 = self.vertex_heights[z0 * AKM_HEIGHT_DIM + x0] as f32;
        let h10 = self.vertex_heights[z0 * AKM_HEIGHT_DIM + x0 + 1] as f32;
        let h01 = self.vertex_heights[(z0 + 1) * AKM_HEIGHT_DIM + x0] as f32;
        let h11 = self.vertex_heights[(z0 + 1) * AKM_HEIGHT_DIM + x0 + 1] as f32;
        let top = h00 * (1.0 - tx) + h10 * tx;
        let bot = h01 * (1.0 - tx) + h11 * tx;
        (top * (1.0 - tz) + bot * tz) * HEIGHT_SCALE
    }

    /// Decodes the 80-byte environment/lighting footer (`0x30208..0x30258`) into typed fields.
    #[must_use]
    pub fn environment_footer(&self) -> AkmEnvironmentFooter {
        let lp = &self.light_params;
        AkmEnvironmentFooter {
            fog_color: lp[0],
            sky_texture_id: u16::from_le_bytes([lp[1][0], lp[1][1]]),
            weather_kind: lp[1][2],
            unused_0x07: lp[1][3],
            fog_start: f32::from_le_bytes(lp[2]),
            fog_end: f32::from_le_bytes(lp[3]),
            sun_diffuse: lp[4],
            sun_ambient: lp[5],
            ambient_rgb_scale: [
                f32::from_le_bytes(lp[6]),
                f32::from_le_bytes(lp[7]),
                f32::from_le_bytes(lp[8]),
            ],
            extra_colors: [lp[9], lp[10], lp[11], lp[12], lp[13], lp[14], lp[15]],
            tail_floats: self.tail_floats,
        }
    }
}

/// Decodes an `.akm` tile ID into `(material_a, material_b, variant)` using the confirmed
/// triangular-40 indexing (`0 <= a <= b < 40`, `0 <= v < 5`).
///
/// Returns `None` for `>= 4095`, the texture-availability cutoff in the current
/// assets; ID `0` is a valid tile and decodes to `(0, 0, 0)`.
pub fn decode_akm_tile_id(tile_id: u16) -> Option<(u8, u8, u8)> {
    if tile_id >= AKM_VOID_TILE_BASE {
        return None;
    }
    let pair_idx = (tile_id as usize) / AKM_TILE_VARIANTS;
    let variant = ((tile_id as usize) % AKM_TILE_VARIANTS) as u8;
    let mut rem = pair_idx;
    for a in 0..AKM_TILE_MATERIALS {
        let row_len = AKM_TILE_MATERIALS - a;
        if rem < row_len {
            let b = a + rem;
            return Some((a as u8, b as u8, variant));
        }
        rem -= row_len;
    }
    None
}

pub fn parse_akm(data: &[u8]) -> Result<AkmFile, MapError> {
    if data.len() != AKM_FILE_BYTES {
        return Err(MapError::InvalidSize {
            kind: ".akm",
            expected: AKM_FILE_BYTES,
            actual: data.len(),
        });
    }
    let mut cur = Cursor::new(data);
    let zone_tag_len = cur.read_u8()?;
    if zone_tag_len != AKM_ZONE_TAG_LEN {
        return Err(MapError::UnsupportedAkmZoneTagLen {
            expected: AKM_ZONE_TAG_LEN,
            found: zone_tag_len,
        });
    }
    let z = cur.take(3)?;
    let zone_tag = [z[0], z[1], z[2]];
    let sector_x = cur.read_u8()?;
    let sector_y = cur.read_u8()?;

    let mut tiles = Vec::with_capacity(AKM_TILE_DIM * AKM_TILE_DIM);
    for _ in 0..(AKM_TILE_DIM * AKM_TILE_DIM) {
        tiles.push(AkmTileCell {
            layer0_tile_id: cur.read_u16()?,
            layer0_rot: cur.read_u8()?,
            pad_0x03: cur.read_u8()?,
            layer1_tile_id: cur.read_u16()?,
            layer1_rot: cur.read_u8()?,
            pad_0x07: cur.read_u8()?,
            pad_0x08: cur.read_u8()?,
            pad_0x09: cur.read_u8()?,
        });
    }

    let mut vertex_heights = Vec::with_capacity(AKM_HEIGHT_DIM * AKM_HEIGHT_DIM);
    for _ in 0..(AKM_HEIGHT_DIM * AKM_HEIGHT_DIM) {
        vertex_heights.push(cur.read_i16()?);
    }

    let mut light_params = [[0u8; 4]; 16];
    for slot in &mut light_params {
        let b = cur.take(4)?;
        *slot = [b[0], b[1], b[2], b[3]];
    }

    let tail_floats = [
        cur.read_f32(".akm")?,
        cur.read_f32(".akm")?,
        cur.read_f32(".akm")?,
        cur.read_f32(".akm")?,
    ];

    Ok(AkmFile {
        zone_tag_len,
        zone_tag,
        sector_x,
        sector_y,
        tiles,
        vertex_heights,
        light_params,
        tail_floats,
    })
}

// ---------------------------------------------------------------------------
// z*.dat — Sector Object Placements (2 B header + N * 40 B records)
// ---------------------------------------------------------------------------

/// One object placement decoded from a sector file.
#[derive(Debug, Clone, PartialEq)]
pub struct ZDatObject {
    /// Mesh ID into `Objects/MeshList.bin`.
    pub mesh_id: u32,
    /// Sector-local X in `[0, 256]` (D3D9 LH).
    pub pos_x: f32,
    /// Sector-local Z in `[0, 256]` (D3D9 LH).
    pub pos_z: f32,
    /// World height Y in meters (D3D9 LH, `+Y` up).
    pub pos_y: f32,
    /// Euler rotation angles in radians, applied in file order. Empirical data supports
    /// `rot_rad[0]` as yaw around `+Y`; the exact pitch/roll axis mapping is not statically
    /// proven because the client's matrix builder is runtime-initialized `[HYPOTHESIS]`.
    pub rot_rad: [f32; 3],
    /// Two `u16` water-surface texture IDs (`0xFFFFFFFF` on `99.94%` of objects;
    /// non-`0xFFFFFFFF` values occur on `WATER*` planes). The client uses them only
    /// for `JWater2` meshes `0x1452`/`0x1453` and treats values `< 0x800` as
    /// texture indices. The historical name `color_flags` is misleading.
    pub color_flags: u32,
    /// Scale at `+0x20`. For generic props the client copies this single value into both mesh
    /// renderer scale fields, producing a uniform `(s, s, s)` scale `[CONFIRMED]`.
    pub scale_xz: f32,
    /// Raw `+0x24` float. The generic client path ignores it; only special object types
    /// (`0x1452`, `0x1453`, `0x1458`, `0x1459`) read it. The legacy name is not a generic Y scale.
    pub scale_y: f32,
}

impl ZDatObject {
    /// Decodes `color_flags` (`0x1C`) when present (not `0xFFFFFFFF`) as `(primary_u16, optional_secondary_u16)`.
    ///
    /// Across all `134,432` placements in Client A, `77 / 77` (`100%`) of non-`0xFFFFFFFF` entries
    /// occur exclusively on `WATER*` meshes.
    #[must_use]
    pub const fn water_params(&self) -> Option<(u16, Option<u16>)> {
        if self.color_flags == 0xFFFF_FFFF {
            return None;
        }
        let lo = (self.color_flags & 0xFFFF) as u16;
        let hi = (self.color_flags >> 16) as u16;
        Some((lo, if hi == 0xFFFF { None } else { Some(hi) }))
    }
}

/// Parsed sector object placements.
#[derive(Debug, Clone, PartialEq)]
pub struct ZDatFile {
    /// Sector X coordinate.
    pub sector_x: u8,
    /// Sector Y coordinate.
    pub sector_y: u8,
    /// Object placements decoded from the sector.
    pub objects: Vec<ZDatObject>,
}

/// Optional companion `Env/z01XXYY.scl` water-plane scale override table
/// (`u32 count` + `count x [f32; 2]` `(scale_x, scale_z)` pairs).
#[derive(Debug, Clone, PartialEq)]
pub struct SclFile {
    /// Scale values decoded from the source file.
    pub scales: Vec<[f32; 2]>,
}

pub fn parse_scl(data: &[u8]) -> Result<SclFile, MapError> {
    if data.len() < 4 {
        return Err(MapError::UnexpectedEof {
            offset: 0,
            need: 4,
            len: data.len(),
        });
    }
    let mut cur = Cursor::new(data);
    let count = cur.read_u32()? as usize;
    let expected = 4usize.saturating_add(count.saturating_mul(8));
    if data.len() < expected {
        return Err(MapError::UnexpectedEof {
            offset: 4,
            need: count * 8,
            len: data.len(),
        });
    }
    let mut scales = Vec::with_capacity(count);
    for _ in 0..count {
        let sx = cur.read_f32("z*.scl")?;
        let sz = cur.read_f32("z*.scl")?;
        scales.push([sx, sz]);
    }
    Ok(SclFile { scales })
}

pub fn parse_zdat(data: &[u8]) -> Result<ZDatFile, MapError> {
    if data.len() < 2 || !(data.len() - 2).is_multiple_of(ZDAT_RECORD_BYTES) {
        return Err(MapError::InvalidZDatSize { actual: data.len() });
    }
    let mut cur = Cursor::new(data);
    let sector_x = cur.read_u8()?;
    let sector_y = cur.read_u8()?;
    let count = (data.len() - 2) / ZDAT_RECORD_BYTES;
    let mut objects = Vec::with_capacity(count);
    for _ in 0..count {
        let mesh_id = cur.read_u32()?;
        let pos_x = cur.read_f32("z*.dat")?;
        let pos_z = cur.read_f32("z*.dat")?;
        let pos_y = cur.read_f32("z*.dat")?;
        let rot_rad = [
            cur.read_f32("z*.dat")?,
            cur.read_f32("z*.dat")?,
            cur.read_f32("z*.dat")?,
        ];
        let color_flags = cur.read_u32()?;
        let scale_xz = cur.read_f32("z*.dat")?;
        let scale_y = cur.read_f32("z*.dat")?;
        objects.push(ZDatObject {
            mesh_id,
            pos_x,
            pos_z,
            pos_y,
            rot_rad,
            color_flags,
            scale_xz,
            scale_y,
        });
    }
    Ok(ZDatFile {
        sector_x,
        sector_y,
        objects,
    })
}

// ---------------------------------------------------------------------------
// NaviMeshData.nvi — Global Navigation Mesh (magic 7777)
// ---------------------------------------------------------------------------

/// One navigation mesh cell.
#[derive(Debug, Clone, PartialEq)]
pub struct NviCell {
    /// Sector X coordinate.
    pub sector_x: u32,
    /// Sector Y coordinate.
    pub sector_y: u32,
    /// Cell X coordinate within the sector.
    pub sub_x: u32,
    /// Cell Y coordinate within the sector.
    pub sub_y: u32,
    /// Sector-local D3D9 LH vertices `[x, y_up, z]`.
    pub vertices: Vec<[f32; 3]>,
    /// Triangle index triples into `vertices`.
    pub triangles: Vec<[u16; 3]>,
}

/// Parsed navigation mesh data.
#[derive(Debug, Clone, PartialEq)]
pub struct NviFile {
    /// Magic number from the source header.
    pub magic: u32,
    /// Number of sector groups declared by the source.
    pub sector_groups: u32,
    /// Decoded navigation cells.
    pub cells: Vec<NviCell>,
}

pub fn parse_nvi(data: &[u8]) -> Result<NviFile, MapError> {
    let mut cur = Cursor::new(data);
    let magic = cur.read_u32()?;
    if magic != NVI_MAGIC {
        return Err(MapError::InvalidNviMagic {
            expected: NVI_MAGIC,
            found: magic,
        });
    }
    let sector_groups = cur.read_u32()?;
    let mut cells = Vec::new();
    for _ in 0..sector_groups {
        let inner_count = cur.read_u32()?;
        for _ in 0..inner_count {
            let sector_x = cur.read_u32()?;
            let sector_y = cur.read_u32()?;
            let sub_x = cur.read_u32()?;
            let sub_y = cur.read_u32()?;
            let nverts = cur.read_u32()? as usize;
            let vert_bytes = nverts.checked_mul(12).ok_or(MapError::UnexpectedEof {
                offset: cur.pos,
                need: usize::MAX,
                len: data.len(),
            })?;
            if cur.pos.saturating_add(vert_bytes) > data.len() {
                return Err(MapError::UnexpectedEof {
                    offset: cur.pos,
                    need: vert_bytes,
                    len: data.len(),
                });
            }
            let mut vertices = Vec::with_capacity(nverts);
            for _ in 0..nverts {
                let x = cur.read_f32(".nvi")?;
                let y = cur.read_f32(".nvi")?;
                let z = cur.read_f32(".nvi")?;
                vertices.push([x, y, z]);
            }
            let ntris = cur.read_u32()? as usize;
            let tri_bytes = ntris.checked_mul(6).ok_or(MapError::UnexpectedEof {
                offset: cur.pos,
                need: usize::MAX,
                len: data.len(),
            })?;
            if cur.pos.saturating_add(tri_bytes) > data.len() {
                return Err(MapError::UnexpectedEof {
                    offset: cur.pos,
                    need: tri_bytes,
                    len: data.len(),
                });
            }
            let mut triangles = Vec::with_capacity(ntris);
            for _ in 0..ntris {
                let tri_off = cur.pos;
                let i0 = cur.read_u16()?;
                let i1 = cur.read_u16()?;
                let i2 = cur.read_u16()?;
                for idx in [i0, i1, i2] {
                    if (idx as usize) >= nverts {
                        return Err(MapError::InvalidNviIndex {
                            offset: tri_off,
                            index: idx,
                            vertex_count: nverts,
                        });
                    }
                }
                triangles.push([i0, i1, i2]);
            }
            cells.push(NviCell {
                sector_x,
                sector_y,
                sub_x,
                sub_y,
                vertices,
                triangles,
            });
        }
    }
    if cur.pos != data.len() {
        return Err(MapError::TrailingBytes {
            kind: ".nvi",
            offset: cur.pos,
            remaining: data.len() - cur.pos,
        });
    }
    Ok(NviFile {
        magic,
        sector_groups,
        cells,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_synthetic_hgt_att_clr() {
        let mut hgt_raw = vec![0u8; SECTOR_U16_GRID_BYTES];
        hgt_raw[0..2].copy_from_slice(&(-150i16).to_le_bytes());
        hgt_raw[2..4].copy_from_slice(&(250i16).to_le_bytes());
        let hgt = parse_hgt(&hgt_raw).expect("hgt");
        assert_eq!(hgt.width, 256);
        assert!((hgt.sample_world_y(0, 0) - (-15.0)).abs() < 1e-5);
        assert!((hgt.sample_world_y(1, 0) - 25.0).abs() < 1e-5);

        let mut att_raw = vec![0u8; SECTOR_U16_GRID_BYTES];
        att_raw[0..2].copy_from_slice(&0x0021u16.to_le_bytes());
        att_raw[2..4].copy_from_slice(&0x0004u16.to_le_bytes());
        let att = parse_att(&att_raw).expect("att");
        assert_eq!(att.cells[0], 0x0021);
        assert!(!att_flags::is_walkable(att.cells[0]));
        assert!(att_flags::is_walkable(att.cells[1]));
        assert!(!att_flags::is_walkable(att_flags::SECONDARY_BLOCKED));
        assert!(!att_flags::is_walkable(att_flags::DYNAMIC_BLOCKED));
        assert_eq!(att_flags::bit_name(9), "dynamic_blocked");
        assert_eq!(
            att_flags::flag_names(att.cells[0]),
            vec!["blocked", "region_flag_a"]
        );
        assert_eq!(att_flags::flag_names(att.cells[1]), vec!["town_safe_zone"]);
        assert!(parse_att(&[]).is_err());

        let mut clr_raw = vec![0u8; SECTOR_U16_GRID_BYTES];
        clr_raw[0..2].copy_from_slice(&0x8430u16.to_le_bytes());
        let clr = parse_clr(&clr_raw).expect("clr");
        let rgb = decode_rgb565(clr.rgb565[0]);
        assert_eq!(rgb, [132, 134, 132]);
    }

    #[test]
    fn parses_synthetic_akm_and_decodes_triangular_tile_ids() {
        assert_eq!(decode_akm_tile_id(0), Some((0, 0, 0)));
        assert_eq!(decode_akm_tile_id(4095), None);
        assert_eq!(decode_akm_tile_id(1), Some((0, 0, 1)));
        assert_eq!(decode_akm_tile_id(200), Some((1, 1, 0)));
        assert_eq!(decode_akm_tile_id(3770), Some((29, 29, 0)));

        let mut raw = vec![0u8; AKM_FILE_BYTES];
        raw[0] = 3;
        raw[1..4].copy_from_slice(b"z01");
        raw[4] = 8;
        raw[5] = 8;
        raw[6..8].copy_from_slice(&200u16.to_le_bytes());
        raw[163_846..163_848].copy_from_slice(&100i16.to_le_bytes());
        // Footer at 0x30208: +0x04 sky_texture_id=1001 (u16), +0x06 weather_kind=2, +0x07 unused,
        // +0x08 fog_start=20.0, +0x0C fog_end=250.0, +0x18 ambient=0.15
        raw[0x3020C..0x30210].copy_from_slice(&[0xE9, 0x03, 2, 0]);
        raw[0x30210..0x30214].copy_from_slice(&20.0f32.to_le_bytes());
        raw[0x30214..0x30218].copy_from_slice(&250.0f32.to_le_bytes());
        raw[0x30220..0x30224].copy_from_slice(&0.15f32.to_le_bytes());
        let akm = parse_akm(&raw).expect("akm");
        assert_eq!((akm.sector_x, akm.sector_y), (8, 8));
        assert_eq!(akm.tiles[0].layer0_tile_id, 200);
        assert!((akm.sample_bilinear_y(0.0, 0.0) - 10.0).abs() < 1e-5);
        let env = akm.environment_footer();
        assert_eq!(
            (env.sky_texture_id, env.weather_kind, env.unused_0x07),
            (1001, 2, 0)
        );
        assert!((env.fog_start - 20.0).abs() < 1e-5);
        assert!((env.fog_end - 250.0).abs() < 1e-5);
        assert!((env.ambient_rgb_scale[0] - 0.15).abs() < 1e-5);
    }

    #[test]
    fn parses_synthetic_zdat_and_nvi() {
        let mut zraw = vec![8u8, 8u8];
        zraw.extend_from_slice(&3762u32.to_le_bytes());
        for f in [120.5f32, 64.0, 10.2, 1.57, 0.0, 0.0] {
            zraw.extend_from_slice(&f.to_le_bytes());
        }
        zraw.extend_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
        zraw.extend_from_slice(&1.25f32.to_le_bytes());
        zraw.extend_from_slice(&1.50f32.to_le_bytes());
        // Second object: water plane with water_params (0x0198, None)
        zraw.extend_from_slice(&12u32.to_le_bytes());
        for f in [60.0f32, 80.0, -2.0, 0.0, 0.0, 0.0] {
            zraw.extend_from_slice(&f.to_le_bytes());
        }
        zraw.extend_from_slice(&0xFFFF_0198u32.to_le_bytes());
        zraw.extend_from_slice(&1.0f32.to_le_bytes());
        zraw.extend_from_slice(&1.0f32.to_le_bytes());
        let zd = parse_zdat(&zraw).expect("zdat");
        assert_eq!(zd.objects.len(), 2);
        assert_eq!(zd.objects[0].mesh_id, 3762);
        assert_eq!(zd.objects[0].water_params(), None);
        assert_eq!(zd.objects[1].water_params(), Some((0x0198, None)));
        assert!(parse_zdat(&[0u8; 5]).is_err());

        let mut nraw = Vec::new();
        for w in [NVI_MAGIC, 1, 1, 8, 8, 0, 0, 3] {
            nraw.extend_from_slice(&w.to_le_bytes());
        }
        for v in [[0.0f32, 1.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, 1.0]] {
            for c in v {
                nraw.extend_from_slice(&c.to_le_bytes());
            }
        }
        nraw.extend_from_slice(&1u32.to_le_bytes());
        for idx in [0u16, 1, 2] {
            nraw.extend_from_slice(&idx.to_le_bytes());
        }
        let nvi = parse_nvi(&nraw).expect("nvi");
        assert_eq!(nvi.cells.len(), 1);
        assert_eq!(nvi.cells[0].triangles, vec![[0, 1, 2]]);
    }
}
